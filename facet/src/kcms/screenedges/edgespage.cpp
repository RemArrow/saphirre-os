/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2008 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "edgespage.h"
#include "facet/edgespage.h"
#include "facet/edgeuse.h"
#include "kwinscreenedge.h"

#include <kwin_effects_interface.h>

#include <KConfigGroup>
#include <KPackage/PackageLoader>
#include <KSharedConfig>
#include <QDBusConnection>
#include <QDBusMessage>

namespace KWin
{

// The edges of one effect or script
struct EdgesPage::PluginEdges : KConfigSkeleton
{
    PluginEdges(const QString &group, const QString &key, QObject *parent)
        : KConfigSkeleton(QStringLiteral("kwinrc"), parent)
    {
        setCurrentGroup(group);
        list = addItemStringList(key, edges, {QString::number(ElectricNone)});
    }
    KConfigSkeletonItem *list;
    QStringList edges;
};

// What the settings say, as numbers. Something else that a newer version has written there isn't the edge number 0: it gets a
// number that no edge has, by its place, so that it can stay.
static QList<int> numbers(const QStringList &list)
{
    QList<int> numbers;
    for (const QString &entry : list) {
        bool known;
        const int number = entry.toInt(&known);
        numbers << (known && number >= 0 ? number : -1 - int(numbers.size()));
    }
    return numbers;
}

EdgesPage::EdgesPage(QObject *parent, const KPluginMetaData &data, bool touch)
    : KCModule(parent, data)
    , m_touch(touch)
{
}

KConfigSkeletonItem *EdgesPage::listOf(const char *setting) const
{
    return m_settings->findItem(QString::fromLatin1(m_touch ? "Touch" : "") + QLatin1StringView(setting));
}

void EdgesPage::init(KWinScreenEdge *form, KConfigSkeleton *settings, const QList<KPluginMetaData> &effects)
{
    m_form = form;
    m_settings = settings;
    const auto config = KSharedConfig::openConfig(QStringLiteral("kwinrc"));
    const KConfigGroup plugins(config, QStringLiteral("Plugins"));
    const QString focusPolicy = KConfigGroup(config, QStringLiteral("Windows")).readEntry("FocusPolicy", QString());
    const bool click = focusPolicy != "FocusStrictlyUnderMouse" && focusPolicy != "FocusUnderMouse";

    Facet::EdgeTask task;
    for (int number = 0; Facet::facet_edgespage_task(number, &task); ++number) {
        KLocalizedString name = task.name.localized();
        if (task.of) {
            name = name.subs(ki18nd(TRANSLATION_DOMAIN, task.of).toString());
        }
        m_form->monitorAddItem(name.toString());
        m_form->monitorItemSetEnabled(number, (!task.click || click) && (!task.effect || plugins.readEntry(QString::fromLatin1(task.effect) + QLatin1StringView("Enabled"), true)));
    }

    addPlugins(QStringLiteral("Effect-"), effects);
    addPlugins(QStringLiteral("Script-"), KPackage::PackageLoader::self()->listPackages(QStringLiteral("KWin/Script"), QStringLiteral("kwin/scripts/")));

    for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
        if (const KConfigSkeletonItem *edge = m_settings->findItem(QLatin1StringView(Facet::facet_edgespage_name(border)))) {
            m_form->monitorEnableEdge(ElectricBorder(border), !edge->isImmutable());
        }
    }
}

void EdgesPage::addPlugins(const QString &kind, const QList<KPluginMetaData> &plugins)
{
    const KConfigGroup config(KSharedConfig::openConfig(QStringLiteral("kwinrc")), QStringLiteral("Plugins"));
    for (const KPluginMetaData &plugin : plugins) {
        if (!plugin.value(QStringLiteral("X-KWin-Border-Activate"), false) || !config.readEntry(plugin.pluginId() + QStringLiteral("Enabled"), plugin.isEnabledByDefault())) {
            continue;
        }
        if (kind == QLatin1StringView("Effect-")) {
            m_effects << plugin.pluginId();
        }
        m_form->monitorAddItem(plugin.name());
        m_plugins << new PluginEdges(kind + plugin.pluginId(), m_touch ? QStringLiteral("TouchBorderActivate") : QStringLiteral("BorderActivate"), this);
    }
}

// Goes through everything that has a list of edges, with its number in the menu.
template<typename F>
void EdgesPage::forEachList(F &&with) const
{
    int number = 0;
    for (Facet::EdgeTask task; Facet::facet_edgespage_task(number, &task); ++number) {
        if (task.setting) {
            with(number, listOf(task.setting));
        }
    }
    for (const PluginEdges *plugin : m_plugins) {
        with(number++, plugin->list);
    }
}

void EdgesPage::loadSettings()
{
    m_settings->load();
    for (PluginEdges *plugin : std::as_const(m_plugins)) {
        plugin->load();
    }
    showSettings();
}

void EdgesPage::showSettings()
{
    Facet::Edges edges = m_form->reference(), defaults = m_form->defaults();
    for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
        if (const KConfigSkeletonItem *edge = m_settings->findItem(QLatin1StringView(Facet::facet_edgespage_name(border)))) {
            edges[border] = Facet::facet_edge_action(edge->property().toString());
            defaults[border] = Facet::facet_edge_action(edge->getDefault().toString());
        }
    }
    forEachList([&](int number, const KConfigSkeletonItem *list) {
        const auto now = numbers(list->property().toStringList()), usual = numbers(list->getDefault().toStringList());
        Facet::facet_edgespage_give(edges, number, now.constData(), now.size());
        Facet::facet_edgespage_give(defaults, number, usual.constData(), usual.size());
    });
    m_form->setReference(edges, defaults);
}

void EdgesPage::saveSettings()
{
    const Facet::Edges edges = m_form->selected(), had = m_form->reference();
    for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
        KConfigSkeletonItem *edge = m_settings->findItem(QLatin1StringView(Facet::facet_edgespage_name(border)));
        if (edge && !edge->isImmutable()) {
            if (const char *action = Facet::facet_edgespage_written(edges[border], had[border], edge->property().toString())) {
                edge->setProperty(QString::fromLatin1(action));
            }
        }
    }
    forEachList([&](int number, KConfigSkeletonItem *list) {
        if (!list->isImmutable()) {
            const QStringList said = list->property().toStringList();
            const QList<int> before = numbers(said);
            QList<int> now(before.size() + ELECTRIC_COUNT);
            now.resize(Facet::facet_edgespage_list(edges, had, number, before.constData(), before.size(), now.data()));
            if (now != before) {
                QStringList says;
                for (int edge : std::as_const(now)) {
                    says << (edge < 0 ? said[-1 - edge] : QString::number(edge));
                }
                list->setProperty(says);
            }
        }
    });
    m_settings->save();
    for (PluginEdges *plugin : std::as_const(m_plugins)) {
        plugin->save();
    }
}

void EdgesPage::reconfigure()
{
    QDBusConnection::sessionBus().send(QDBusMessage::createSignal(QStringLiteral("/KWin"), QStringLiteral("org.kde.KWin"), QStringLiteral("reloadConfig")));
    OrgKdeKwinEffectsInterface interface(QStringLiteral("org.kde.KWin"), QStringLiteral("/Effects"), QDBusConnection::sessionBus());
    interface.reconfigureEffect(QStringLiteral("overview"));
    interface.reconfigureEffect(QStringLiteral("windowview"));
    for (const QString &effect : std::as_const(m_effects)) {
        interface.reconfigureEffect(effect);
    }
}

} // namespace

#include "moc_edgespage.cpp"
