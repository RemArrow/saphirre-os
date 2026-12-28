/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2008 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "touch.h"

#include <KPackage/PackageLoader>
#include <KPluginFactory>
#include <QVBoxLayout>

#include "kwintouchscreendata.h"
#include "kwintouchscreenedgeconfigform.h"
#include "kwintouchscreenmoduledata.h"
#include "kwintouchscreensettings.h"

K_PLUGIN_FACTORY_WITH_JSON(KWinScreenEdgesConfigFactory, "kcm_kwintouchscreen.json", registerPlugin<KWin::KWinScreenEdgesConfig>(); registerPlugin<KWin::KWinTouchScreenModuleData>();)

namespace KWin
{

KWinScreenEdgesConfig::KWinScreenEdgesConfig(QObject *parent, const KPluginMetaData &data)
    : EdgesPage(parent, data, true)
    , m_form(new KWinTouchScreenEdgeConfigForm(widget()))
    , m_data(new KWinTouchScreenData(this))
{
    QVBoxLayout *layout = new QVBoxLayout(widget());
    layout->addWidget(m_form);

    // Fingers can't swipe in from corners.
    for (ElectricBorder corner : {ElectricTopLeft, ElectricTopRight, ElectricBottomRight, ElectricBottomLeft}) {
        m_form->monitorHideEdge(corner, true);
    }
    init(m_form, m_data->settings(),
         KPackage::PackageLoader::self()->listPackages(QStringLiteral("KWin/Script"), QStringLiteral("kwin/builtin-effects/"))
             + KPackage::PackageLoader::self()->listPackages(QStringLiteral("KWin/Script"), QStringLiteral("kwin/effects/")));

    connect(m_form, &KWinTouchScreenEdgeConfigForm::saveNeededChanged, this, &KWinScreenEdgesConfig::unmanagedWidgetChangeState);
    connect(m_form, &KWinTouchScreenEdgeConfigForm::defaultChanged, this, &KWinScreenEdgesConfig::unmanagedWidgetDefaultState);
}

KWinScreenEdgesConfig::~KWinScreenEdgesConfig() = default;

void KWinScreenEdgesConfig::load()
{
    KCModule::load();
    loadSettings();
    m_form->reload();
}

void KWinScreenEdgesConfig::save()
{
    saveSettings();

    // Reload saved settings to ScreenEdge UI
    showSettings();
    m_form->reload();

    reconfigure();
    KCModule::save();
}

void KWinScreenEdgesConfig::defaults()
{
    m_form->setDefaults();

    KCModule::defaults();
}

} // namespace

#include "touch.moc"

#include "moc_touch.cpp"
