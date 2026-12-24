// SPDX-FileCopyrightText: 2013 Aurélien Gâteau <agateau@kde.org>
// SPDX-FileCopyrightText: 2014-2015 Eike Hein <hein@kde.org>
// SPDX-FileCopyrightText: 2026 Saphirre OS
// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import org.kde.plasma.extras as PlasmaExtras
import Saphirre.Desktop

// What a right click on an app offers: pinning, and the actions the app and KDE add.
Item {
    id: root

    required property Item popup
    property Item target: null
    property var entries: []

    function open(item: Item) {
        target = item;
        const pins = popup.launcher.apps.favoritesModel, id = item.model.favoriteId;
        let list = [];
        if (id) {
            list.push(pins.isFavorite(id)
                ? { text: i18n("Unpin"), icon: "window-unpin", pin: () => pins.removeFavorite(id) }
                : { text: i18n("Pin"), icon: "window-pin", pin: () => pins.addFavorite(id) });
        }
        if (/^applications:/.test(id ?? "") && TaskBar.bars.length > 0) {
            const on = TaskBar.isPinned(id);
            list.push({
                text: i18nd("plasma_applet_org.kde.plasma.taskmanager", on ? "Unpin from Task Manager" : "Pin to Task Manager"),
                icon: on ? "window-unpin" : "window-pin",
                pin: () => TaskBar.setPinned(id, !on),
            });
        }
        if (item.model.hasActionList) {
            const more = Array.from(item.model.actionList ?? []);
            if (list.length > 0 && more.length > 0) {
                list.push({ type: "separator" });
            }
            list = list.concat(more);
        }
        if (list.length === 0) {
            return;
        }
        entries = list;
        menu.visualParent = item;
        menu.openRelative();
    }

    PlasmaExtras.Menu {
        id: menu
        placement: PlasmaExtras.Menu.BottomPosedLeftAlignedPopup
    }
    Instantiator {
        model: root.entries
        delegate: entry
        onObjectAdded: (index, object) => menu.addMenuItem(object)
        onObjectRemoved: (index, object) => menu.removeMenuItem(object)
    }
    Component {
        id: submenu
        PlasmaExtras.Menu {}
    }
    Component {
        id: entry
        PlasmaExtras.MenuItem {
            id: item
            required property var modelData
            readonly property PlasmaExtras.Menu below: modelData.subActions ? submenu.createObject(this, { visualParent: action }) : null
            readonly property Instantiator belowItems: Instantiator {
                active: item.below !== null
                model: item.modelData.subActions
                delegate: entry
                onObjectAdded: (index, object) => item.below.addMenuItem(object)
                onObjectRemoved: (index, object) => item.below.removeMenuItem(object)
            }
            text: modelData.text ?? ""
            enabled: modelData.type !== "title" && (modelData.enabled ?? true)
            separator: modelData.type === "separator"
            section: modelData.type === "title"
            icon: modelData.icon ?? null
            checkable: modelData.checkable ?? false
            checked: modelData.checked ?? false
            onClicked: modelData.pin ? modelData.pin() : root.popup.run(root.target.source, root.target.index, modelData.actionId, modelData.actionArgument)
        }
    }
}
