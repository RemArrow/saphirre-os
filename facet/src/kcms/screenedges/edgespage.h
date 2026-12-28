/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include <KCModule>
#include <KConfigSkeleton>

namespace KWin
{

class KWinScreenEdge;

// What the pages for the mouse and for fingers have in common. What edges can be for is in rust/pages/src/edges.rs.
class EdgesPage : public KCModule
{
    Q_OBJECT

protected:
    EdgesPage(QObject *parent, const KPluginMetaData &data, bool touch);

    // Fills the menu of the form. Effects and scripts are in it if they are on and want to be.
    void init(KWinScreenEdge *form, KConfigSkeleton *settings, const QList<KPluginMetaData> &effects);
    void loadSettings();
    void saveSettings();
    // Shows what the settings say.
    void showSettings();
    // Tells KWin.
    void reconfigure();

private:
    struct PluginEdges;
    void addPlugins(const QString &kind, const QList<KPluginMetaData> &plugins);
    KConfigSkeletonItem *listOf(const char *setting) const;
    template<typename F>
    void forEachList(F &&with) const;

    KWinScreenEdge *m_form = nullptr;
    KConfigSkeleton *m_settings = nullptr;
    const bool m_touch;
    QStringList m_effects;
    QList<PluginEdges *> m_plugins; // in the order of the menu
};

} // namespace
