// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// One menu, and the menus in it.
import QtQuick
import QtQuick.Controls as QQC
import Saphirre.Menus

QQC.Menu {
    id: self

    /// Its number in the program
    required property int entry
    /// What it was filled with
    property var known: []
    /// Qt says goodbye a second time when a closed menu is thrown away.
    property bool isOpen: false

    popupType: QQC.Popup.Window
    cascade: true

    onAboutToShow: tell(true)
    onAboutToHide: tell(false)

    function tell(open: bool): void {
        if (open === isOpen) {
            return;
        }
        isOpen = open;
        if (open) {
            Talk.opened(entry);
        } else {
            Talk.closed(entry);
        }
    }

    // Qt stops at both ends.
    function goAround(event: var): void {
        const step = event.key === Qt.Key_Down ? 1 : event.key === Qt.Key_Up ? -1 : 0;
        const can = i => itemAt(i) instanceof QQC.MenuItem && itemAt(i).enabled && itemAt(i).visible;
        let next = currentIndex + step;
        while (next >= 0 && next < count && !can(next)) {
            next += step;
        }
        if (step === 0 || (next >= 0 && next < count)) {
            return;
        }
        next = step > 0 ? 0 : count - 1;
        while (next !== currentIndex && !can(next)) {
            next += step;
        }
        currentIndex = next;
        event.accepted = true;
    }

    Component.onCompleted: contentItem.Keys.pressed.connect(goAround)

    Component {
        id: line

        QQC.MenuSeparator {}
    }

    Component {
        id: item

        QQC.MenuItem {
            required property int entry

            action: QQC.Action {}
            onTriggered: Talk.clicked(entry)
        }
    }

    function dress(at: int, what: var): void {
        const it = itemAt(at);
        it.visible = what.visible;
        it.enabled = what.enabled;
        if (what.kind === "line") {
            return;
        }
        const own = it.subMenu;
        const face = own ?? it.action;
        const isFile = what.icon.startsWith("file:");
        face.icon.name = isFile ? "" : what.icon;
        face.icon.source = isFile ? what.icon : "";
        if (own) {
            own.title = what.text;
            own.fill(what.items);
            return;
        }
        face.text = what.text;
        face.shortcut = what.shortcut || undefined;
        face.checkable = what.kind === "check" || what.kind === "radio";
        face.checked = what.checked;
    }

    function fill(items: var): void {
        const isSame = items.length === known.length && items.every((it, i) => it.id === known[i].id && it.kind === known[i].kind);
        known = items;
        if (!isSame) {
            while (count > 0) {
                const own = menuAt(0);
                if (own) {
                    removeMenu(own);
                } else {
                    removeItem(itemAt(0));
                }
            }
            for (const it of items) {
                if (it.kind === "menu") {
                    // A component can't make itself by name.
                    addMenu(Qt.createComponent("Entries.qml").createObject(self, { entry: it.id }));
                } else {
                    addItem((it.kind === "line" ? line : item).createObject(self.contentItem, it.kind === "line" ? {} : { entry: it.id }));
                }
            }
        }
        items.forEach((it, i) => dress(i, it));
    }

    function find(id: int): var {
        if (entry === id) {
            return self;
        }
        for (let i = 0; i < count; ++i) {
            const found = menuAt(i)?.find(id);
            if (found) {
                return found;
            }
        }
        return null;
    }

    /// Alt and a letter opens the menu with that letter.
    function choose(id: int): void {
        const at = known.findIndex(it => it.id === id);
        if (at < 0) {
            return;
        }
        currentIndex = at;
        menuAt(at)?.open();
    }
}
