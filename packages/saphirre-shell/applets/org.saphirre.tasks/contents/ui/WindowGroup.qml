// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.taskmanager as TaskManager

// The windows of a clicked group. Takes the keyboard and stays until something is chosen.
PlasmaCore.Dialog {
    id: group

    required property TaskManager.TasksModel windows
    property Item button: null
    property real closed: 0

    // The click on the button of an open group already closed it: the popup lost the focus.
    function toggle(item: Item) {
        if (visible || (item === button && Date.now() - closed < 300)) {
            visible = false;
            return;
        }
        button = item;
        cards.current = 0;
        visible = true;
        requestActivate();
        cards.forceActiveFocus();
        Qt.callLater(cards.show, 0);
    }

    type: PlasmaCore.Dialog.PopupMenu
    flags: Qt.WindowStaysOnTopHint
    location: Plasmoid.location
    visualParent: button
    hideOnWindowDeactivate: true
    onVisibleChanged: if (!visible) closed = Date.now()

    mainItem: WindowCards {
        id: cards
        windows: group.windows
        button: group.button
        choosing: true
        focus: true
        onDone: group.visible = false
        onCountChanged: if (count === 0) group.visible = false
    }
}
