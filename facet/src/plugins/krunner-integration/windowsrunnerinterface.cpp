/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Martin Gräßlin <kde@martin-graesslin.com>
    SPDX-FileCopyrightText: 2020 Benjamin Port <benjamin.port@enioka.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "windowsrunnerinterface.h"

#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"

#include "facet/search.h"
#include "krunner1adaptor.h"
#include <KLocalizedString>
#include <ranges>

namespace KWin
{

WindowsRunner::WindowsRunner()
{
    new Krunner1Adaptor(this);
    qDBusRegisterMetaType<RemoteMatch>();
    qDBusRegisterMetaType<RemoteMatches>();
    qDBusRegisterMetaType<RemoteAction>();
    qDBusRegisterMetaType<RemoteActions>();
    qDBusRegisterMetaType<RemoteImage>();
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/WindowsRunner"), this);
    QDBusConnection::sessionBus().registerService(QStringLiteral("org.kde.KWin"));
}

// Some windows never get a title.
static Facet::Utf16 view(const QString &text)
{
    Facet::Utf16 letters(text);
    letters.data = text.isNull() ? nullptr : letters.data;
    return letters;
}

RemoteMatches WindowsRunner::Match(const QString &searchTerm)
{
    const QString words[] = {
        i18nc("Note this is a KRunner keyword", "activate"),
        i18nc("Note this is a KRunner keyword", "close"),
        i18nc("Note this is a KRunner keyword", "min"),
        i18nc("Note this is a KRunner keyword", "minimize"),
        i18nc("Note this is a KRunner keyword", "max"),
        i18nc("Note this is a KRunner keyword", "maximize"),
        i18nc("Note this is a KRunner keyword", "fullscreen"),
        i18nc("Note this is a KRunner keyword", "shade"),
        i18nc("Note this is a KRunner keyword", "keep above"),
        i18nc("Note this is a KRunner keyword", "keep below"),
        i18nc("Note this is a KRunner keyword", "window"),
        i18nc("Note this is a KRunner keyword", "name"),
        i18nc("Note this is a KRunner keyword", "appname"),
        i18nc("Note this is a KRunner keyword", "desktop"),
    };
    const auto manager = VirtualDesktopManager::self();
    const QList<VirtualDesktop *> desktops = manager->desktops();
    const QStringList names = desktops | std::views::transform(&VirtualDesktop::name) | std::ranges::to<QList>();
    std::vector<Facet::SearchDesktop> places;
    for (int i = 0; i < desktops.size(); ++i) {
        places.push_back({view(names[i]), desktops[i]->x11DesktopNumber()});
    }

    struct Listed
    {
        const Window *window;
        QString title, app; // for as long as Rust looks at them
    };
    std::vector<Listed> listed;
    for (const Window *window : Workspace::self()->windows()) {
        if (!window->isUnmanaged() && window->isNormalWindow()) {
            listed.push_back({window, window->caption(), window->resourceClass()});
        }
    }
    std::vector<Facet::SearchWindow> windows;
    for (const auto &[window, title, app] : listed) {
        uint64_t on = 0;
        for (int i = 0; i < desktops.size(); ++i) {
            on |= uint64_t(window->isOnAllDesktops() || window->desktops().contains(desktops[i])) << i;
        }
        uint32_t allows = 0;
        for (int action = ActivateAction; action <= int(KeepBelowAction); ++action) {
            allows |= uint32_t(actionSupported(window, WindowsRunnerAction(action))) << action;
        }
        windows.push_back({view(title), view(app), on, allows});
    }

    Facet::RunnerSearch all{
        .words = {view(words[0]), view(words[1]), view(words[2]), view(words[3]), view(words[4]), view(words[5]), view(words[6]), view(words[7]), view(words[8]), view(words[9]), view(words[10]), view(words[11]), view(words[12]), view(words[13])},
        .windows = windows.data(),
        .windowsLen = windows.size(),
        .desktops = places.data(),
        .desktopsLen = places.size(),
        .current = desktops.indexOf(manager->currentDesktop()),
        .matches = [](Facet::Utf16 text, Facet::SearchHow how, Facet::Utf16 part) {
            const QStringView whole(text.data, text.len), other(part.data, part.len);
            switch (how) {
            case Facet::SearchHow::Starts:
                return whole.startsWith(other, Qt::CaseInsensitive);
            case Facet::SearchHow::Ends:
                return whole.endsWith(other, Qt::CaseInsensitive);
            case Facet::SearchHow::Has:
                return whole.contains(other, Qt::CaseInsensitive);
            }
            Q_UNREACHABLE();
        },
        .number = [](Facet::Utf16 text) {
            // As KWin reads it: a number that is too large loses its higher bits.
            return QVariant(text.string()).toUInt();
        },
    };
    RemoteMatches matches;
    auto add = [&](const Facet::SearchFound &found) {
        const auto action = WindowsRunnerAction(found.action);
        matches << (action == ActivateDesktopAction ? desktopMatch(desktops[found.place], action, found.relevance)
                                                    : windowsMatch(listed[found.place].window, action, found.relevance, found.isBest ? HighestCategoryRelevance : LowCategoryRelevance));
    };
    Facet::facet_search(view(searchTerm), all, &add, [](void *context, const Facet::SearchFound &found) {
        (*static_cast<decltype(&add)>(context))(found);
    });
    return matches;
}

void WindowsRunner::Run(const QString &id, const QString &actionId)
{
    // Split id to get actionId and realId. We don't use actionId because our actions list is not constant
    const QStringList parts = id.split(QLatin1Char('_'));
    if (parts.size() != 2) {
        return;
    }

    const auto action = WindowsRunnerAction(parts[0].toInt());
    const auto objectId = parts[1];

    if (action == ActivateDesktopAction) {
        QByteArray desktopId = objectId.toLocal8Bit();
        auto desktop = VirtualDesktopManager::self()->desktopForId(desktopId);
        if (!desktop) {
            return;
        }
        VirtualDesktopManager::self()->setCurrent(desktop);
        return;
    }

    const auto window = workspace()->findWindow(QUuid::fromString(objectId));
    if (!window || !window->isClient()) {
        return;
    }

    switch (action) {
    case ActivateAction:
        workspace()->activateWindow(window);
        break;
    case CloseAction:
        window->closeWindow();
        break;
    case MinimizeAction:
        window->setMinimized(!window->isMinimized());
        break;
    case MaximizeAction:
        window->setMaximize(window->maximizeMode() == MaximizeRestore, window->maximizeMode() == MaximizeRestore);
        break;
    case FullscreenAction:
        window->setFullScreen(!window->isFullScreen());
        break;
    case ShadeAction:
        break;
    case KeepAboveAction:
        window->setKeepAbove(!window->keepAbove());
        break;
    case KeepBelowAction:
        window->setKeepBelow(!window->keepBelow());
        break;
    case ActivateDesktopAction:
        Q_UNREACHABLE();
    }
}

RemoteMatch WindowsRunner::desktopMatch(const VirtualDesktop *desktop, const WindowsRunnerAction action, qreal relevance) const
{
    RemoteMatch match;
    match.id = QString::number(action) + QLatin1Char('_') + desktop->id();
    match.categoryRelevance = HighestCategoryRelevance;
    match.iconName = QStringLiteral("user-desktop");
    match.text = desktop->name();
    match.relevance = relevance;
    match.properties.insert(QStringLiteral("subtext"), i18n("Switch to desktop %1", desktop->name()));
    return match;
}

RemoteMatch WindowsRunner::windowsMatch(const Window *window, const WindowsRunnerAction action, qreal relevance, qreal categoryRelevance) const
{
    RemoteMatch match;
    match.id = QString::number((int)action) + QLatin1Char('_') + window->internalId().toString();
    match.text = window->caption();
    match.iconName = window->icon().name();
    match.relevance = relevance;
    match.categoryRelevance = categoryRelevance;

    const QList<VirtualDesktop *> desktops = window->desktops();
    bool allDesktops = window->isOnAllDesktops();

    const VirtualDesktop *targetDesktop = VirtualDesktopManager::self()->currentDesktop(window->output());
    // Show on current desktop unless window is only attached to other desktop, in this case show on the first attached desktop
    if (!allDesktops && !window->isOnCurrentDesktop() && !desktops.isEmpty()) {
        targetDesktop = desktops.first();
    }

    // When there is no icon name, send a pixmap along instead
    if (match.iconName.isEmpty()) {
        QImage convertedImage = window->icon().pixmap(QSize(64, 64)).toImage().convertToFormat(QImage::Format_RGBA8888);
        RemoteImage remoteImage{
            convertedImage.width(),
            convertedImage.height(),
            static_cast<int>(convertedImage.bytesPerLine()),
            true, // hasAlpha
            8, // bitsPerSample
            4, // channels
            QByteArray(reinterpret_cast<const char *>(convertedImage.constBits()), convertedImage.sizeInBytes())};
        match.properties.insert(QStringLiteral("icon-data"), QVariant::fromValue(remoteImage));
    }

    const QString desktopName = targetDesktop->name();
    switch (action) {
    case CloseAction:
        match.properties[QStringLiteral("subtext")] = i18n("Close running window on %1", desktopName);
        break;
    case MinimizeAction:
        match.properties[QStringLiteral("subtext")] = i18n("(Un)minimize running window on %1", desktopName);
        break;
    case MaximizeAction:
        match.properties[QStringLiteral("subtext")] = i18n("Maximize/restore running window on %1", desktopName);
        break;
    case FullscreenAction:
        match.properties[QStringLiteral("subtext")] = i18n("Toggle fullscreen for running window on %1", desktopName);
        break;
    case ShadeAction:
        match.properties[QStringLiteral("subtext")] = i18n("(Un)shade running window on %1", desktopName);
        break;
    case KeepAboveAction:
        match.properties[QStringLiteral("subtext")] = i18n("Toggle keep above for running window on %1", desktopName);
        break;
    case KeepBelowAction:
        match.properties[QStringLiteral("subtext")] = i18n("Toggle keep below running window on %1", desktopName);
        break;
    case ActivateAction:
    default:
        match.properties[QStringLiteral("subtext")] = i18n("Activate running window on %1", desktopName);
        break;
    }
    return match;
}

bool WindowsRunner::actionSupported(const Window *window, const WindowsRunnerAction action) const
{
    switch (action) {
    case CloseAction:
        return window->isCloseable();
    case MinimizeAction:
        return window->isMinimizable();
    case MaximizeAction:
        return window->isMaximizable();
    case ShadeAction:
        return false;
    case FullscreenAction:
        return window->isFullScreenable();
    case KeepAboveAction:
    case KeepBelowAction:
    case ActivateAction:
    default:
        return true;
    }
}

}

#include "moc_windowsrunnerinterface.cpp"
