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
    using Settings = KDecoration3::DecorationSettings;
    // Says so if it's something new.
    const auto set = [this](auto &what, const auto &now, auto changed) {
        if (what != now) {
            what = now;
            Q_EMIT (decorationSettings()->*changed)(what);
        }
    };
    const auto left = readButtons(config, "ButtonsOnLeft", QStringLiteral("MSE"));
    set(m_leftButtons, left, &Settings::decorationButtonsLeftChanged);
    const auto right = readButtons(config, "ButtonsOnRight", QStringLiteral("HIAX"));
    set(m_rightButtons, right, &Settings::decorationButtonsRightChanged);
    Workspace::self()->applicationMenu()->setViewEnabled((left + right).contains(KDecoration3::DecorationButtonType::ApplicationMenu));
    set(m_closeDoubleClickMenu, config.readEntry("CloseOnDoubleClickOnMenu", false), &Settings::closeOnDoubleClickOnMenuChanged);
    set(m_alwaysShowExcludeFromCapture, config.readEntry("AlwaysShowExcludeFromCapture", false), &Settings::alwaysShowExcludeFromCaptureChanged);

    // A plugin that recommends nothing gets the normal size
    m_autoBorderSize = config.readEntry("BorderSizeAuto", true);
    const QString name = m_autoBorderSize ? Workspace::self()->decorationBridge()->recommendedBorderSize() : config.readEntry("BorderSize", QStringLiteral("Normal"));
    set(m_borderSize, KDecoration3::BorderSize(Facet::facet_decoration_borders(name)), &Settings::borderSizeChanged);
    set(m_font, QFontDatabase::systemFont(QFontDatabase::TitleFont), &Settings::fontChanged);

    Q_EMIT decorationSettings()->reconfigured();
}

}
}

#include "moc_settings.cpp"
