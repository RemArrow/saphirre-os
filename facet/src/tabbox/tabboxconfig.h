/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include <QString>

namespace KWin
{
namespace TabBox
{

/**
 * What the settings say about the window switcher: which windows it lists, in which order, and how it shows them. The numbers
 * are as they are written there, so they can be ones that mean nothing.
 **/
struct TabBoxConfig
{
    enum ClientDesktopMode {
        AllDesktopsClients,
        OnlyCurrentDesktopClients,
        ExcludeCurrentDesktopClients,
    };
    enum ClientActivitiesMode {
        AllActivitiesClients,
        OnlyCurrentActivityClients,
        ExcludeCurrentActivityClients,
    };
    enum ClientApplicationsMode {
        AllWindowsAllApplications,
        OneWindowPerApplication,
        AllWindowsCurrentApplication,
    };
    enum ClientMinimizedMode {
        IgnoreMinimizedStatus,
        ExcludeMinimizedClients,
        OnlyMinimizedClients,
    };
    // Whether there is an entry that hides all windows
    enum ShowDesktopMode {
        DoNotShowDesktopClient,
        ShowDesktopClient,
    };
    enum OrderMinimizedMode {
        NoGroupByMinimized,
        GroupByMinimized, // these come last
    };
    enum ClientMultiScreenMode {
        IgnoreMultiScreen,
        OnlyCurrentScreenClients,
        ExcludeCurrentScreenClients,
    };
    enum ClientSwitchingMode {
        FocusChainSwitching, // the window that was used last comes first
        StackingOrderSwitching,
    };
    enum ShowScreenMode {
        ShowOnActiveScreen,
        ShowOnPrimaryScreen,
    };

    int desktopMode = OnlyCurrentDesktopClients;
    int activitiesMode = OnlyCurrentActivityClients;
    int applicationsMode = AllWindowsAllApplications;
    int orderMinimizedMode = NoGroupByMinimized;
    int minimizedMode = IgnoreMinimizedStatus;
    int showDesktopMode = DoNotShowDesktopClient;
    int multiScreenMode = IgnoreMultiScreen;
    int switchingMode = FocusChainSwitching;
    int showScreenMode = ShowOnActiveScreen;
    bool showTabBox = true;
    bool highlightWindows = true;
    QString layoutName = QStringLiteral("thumbnail_grid"); // the package that is shown
};

} // namespace TabBox
} // namespace KWin
