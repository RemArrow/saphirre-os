/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "settings.h"
#include "appmenu.h"
#include "decorationbridge.h"
#include "facet/decoration.h"
#include "virtualdesktops.h"
#include "workspace.h"

#include <KConfigGroup>
#include <KDecoration3/DecorationSettings>

#include <QFontDatabase>

namespace KWin
{
namespace Decoration
{

SettingsImpl::SettingsImpl(KDecoration3::DecorationSettings *parent)
    : QObject()
    , DecorationSettingsPrivateV2(parent)
    , m_borderSize(KDecoration3::BorderSize::Normal)
{
    readSettings();

    connect(VirtualDesktopManager::self(), &VirtualDesktopManager::countChanged, this, [parent](uint previous, uint current) {
        if (previous != 1 && current != 1) {
            return;
        }
        Q_EMIT parent->onAllDesktopsAvailableChanged(current > 1);
    });
    connect(Workspace::self(), &Workspace::configChanged, this, &SettingsImpl::readSettings);
    connect(Workspace::self()->decorationBridge(), &DecorationBridge::metaDataLoaded, this, &SettingsImpl::readSettings);
}

SettingsImpl::~SettingsImpl() = default;

bool SettingsImpl::isAlphaChannelSupported() const
{
    return true;
}

bool SettingsImpl::isOnAllDesktopsAvailable() const
{
    return VirtualDesktopManager::self()->count() > 1;
}

bool SettingsImpl::isCloseOnDoubleClickOnMenu() const
{
    return m_closeDoubleClickMenu;
}

bool SettingsImpl::isAlwaysShowExcludeFromCapture() const
{
    return m_alwaysShowExcludeFromCapture;
}

static QList<KDecoration3::DecorationButtonType> readButtons(const KConfigGroup &config, const char *key, const QString &without)
{
    const QString text = config.readEntry(key, without);
    QList<int> numbers(text.size());
    numbers.resize(Facet::facet_decoration_buttons(text, numbers.data()));
    QList<KDecoration3::DecorationButtonType> buttons;
    for (int number : std::as_const(numbers)) {
        buttons << KDecoration3::DecorationButtonType(number);
    }
    return buttons;
}

void SettingsImpl::readSettings()
{
    KConfigGroup config = kwinApp()->config()->group(QStringLiteral("org.kde.kdecoration2"));
    const auto left = readButtons(config, "ButtonsOnLeft", QStringLiteral("MSE"));
    if (left != m_leftButtons) {
        m_leftButtons = left;
        Q_EMIT decorationSettings()->decorationButtonsLeftChanged(m_leftButtons);
    }
    const auto right = readButtons(config, "ButtonsOnRight", QStringLiteral("HIAX"));
    if (right != m_rightButtons) {
        m_rightButtons = right;
        Q_EMIT decorationSettings()->decorationButtonsRightChanged(m_rightButtons);
    }
    Workspace::self()->applicationMenu()->setViewEnabled(left.contains(KDecoration3::DecorationButtonType::ApplicationMenu) || right.contains(KDecoration3::DecorationButtonType::ApplicationMenu));
    const bool close = config.readEntry("CloseOnDoubleClickOnMenu", false);
    if (close != m_closeDoubleClickMenu) {
        m_closeDoubleClickMenu = close;
        Q_EMIT decorationSettings()->closeOnDoubleClickOnMenuChanged(m_closeDoubleClickMenu);
    }

    const bool alwaysShowExcludeFromCapture = config.readEntry("AlwaysShowExcludeFromCapture", false);
    if (alwaysShowExcludeFromCapture != m_alwaysShowExcludeFromCapture) {
        m_alwaysShowExcludeFromCapture = alwaysShowExcludeFromCapture;
        Q_EMIT decorationSettings()->alwaysShowExcludeFromCaptureChanged(m_alwaysShowExcludeFromCapture);
    }

    m_autoBorderSize = config.readEntry("BorderSizeAuto", true);

    // A plugin that recommends nothing gets the normal size
    const QString name = m_autoBorderSize ? Workspace::self()->decorationBridge()->recommendedBorderSize() : config.readEntry("BorderSize", QStringLiteral("Normal"));
    const auto size = KDecoration3::BorderSize(Facet::facet_decoration_borders(name));
    if (size != m_borderSize) {
        m_borderSize = size;
        Q_EMIT decorationSettings()->borderSizeChanged(m_borderSize);
    }
    const QFont font = QFontDatabase::systemFont(QFontDatabase::TitleFont);
    if (font != m_font) {
        m_font = font;
        Q_EMIT decorationSettings()->fontChanged(m_font);
    }

    Q_EMIT decorationSettings()->reconfigured();
}

}
}

#include "moc_settings.cpp"
