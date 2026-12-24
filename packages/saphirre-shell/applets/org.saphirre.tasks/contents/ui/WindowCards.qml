// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.pipewire as PipeWire
import org.kde.plasma.components as PC3
import org.kde.taskmanager as TaskManager
import Saphirre.Desktop

// Live pictures of the windows behind a button. Shown in a tooltip, and by WindowGroup.
Item {
    id: cards

    required property TaskManager.TasksModel windows
    property Item button: null
    // Chosen with the keyboard, in a group.
    property bool choosing: false
    property int current: -1
    signal done

    readonly property bool live: Window.window?.visible ?? false
    readonly property bool group: button?.model.IsGroupParent ?? false
    readonly property int count: group ? button.model.ChildCount : button ? 1 : 0
    readonly property int card: Kirigami.Units.gridUnit * 13
    readonly property int fit: Math.max(1, Math.floor((button?.Screen.width ?? 1280) * 0.9 / card))

    implicitWidth: Math.max(1, Math.min(count, fit)) * card
    implicitHeight: Math.max(1, Math.ceil(count / fit)) * Kirigami.Units.gridUnit * 9
    Layout.minimumWidth: implicitWidth
    Layout.maximumWidth: implicitWidth
    Layout.minimumHeight: implicitHeight
    Layout.maximumHeight: implicitHeight

    Keys.onPressed: event => {
        const step = { [Qt.Key_Left]: -1, [Qt.Key_Right]: 1, [Qt.Key_Up]: -fit, [Qt.Key_Down]: fit }[event.key];
        const card = repeater.itemAt(current);
        if (step) {
            current = Math.max(0, Math.min(count - 1, current + step));
        } else if (event.key === Qt.Key_Escape) {
            done();
        } else if (card && [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(event.key)) {
            card.activate();
        } else if (card && event.key === Qt.Key_Delete) {
            windows.requestClose(card.at);
        } else {
            return;
        }
        event.accepted = true;
    }

    Grid {
        id: grid
        columns: cards.fit
        Repeater {
            id: repeater
            model: cards.live ? cards.count : 0
            delegate: Item {
                id: card
                required property int index
                readonly property var at: cards.group ? cards.windows.makeModelIndex(cards.button.index, index) : cards.windows.makeModelIndex(cards.button.index)
                readonly property string title: cards.windows.data(at, Qt.DisplayRole) ?? ""
                readonly property var ids: cards.windows.data(at, TaskManager.AbstractTasksModel.WinIdList) ?? []
                readonly property bool active: cards.windows.data(at, TaskManager.AbstractTasksModel.IsActive) ?? false
                readonly property bool minimized: cards.windows.data(at, TaskManager.AbstractTasksModel.IsMinimized) ?? false

                width: cards.card
                height: Kirigami.Units.gridUnit * 9
                Accessible.role: Accessible.Button
                Accessible.name: title
                Accessible.onPressAction: activate()

                function activate() {
                    cards.windows.requestActivate(at);
                    cards.done();
                }

                Facet {
                    anchors { fill: parent; margins: 3 }
                    color: card.active || card.index === cards.current ? Rice.selected : pick.containsMouse || close.hovered ? Rice.raised : Qt.alpha(Rice.raised, 0)
                    borderWidth: (cards.choosing ? card.index === cards.current : card.active) ? Math.max(1, Rice.border) : 0
                    borderColor: Rice.focusColor
                }
                MouseArea {
                    id: pick
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                    onClicked: event => {
                        if (event.button === Qt.MiddleButton) {
                            cards.windows.requestClose(card.at);
                        } else {
                            card.activate();
                        }
                    }
                }
                ColumnLayout {
                    anchors { fill: parent; margins: Kirigami.Units.largeSpacing }
                    spacing: Kirigami.Units.smallSpacing
                    RowLayout {
                        Layout.preferredHeight: Kirigami.Units.iconSizes.medium * 0.8
                        spacing: Kirigami.Units.smallSpacing
                        Kirigami.Icon {
                            implicitWidth: Kirigami.Units.iconSizes.small
                            implicitHeight: implicitWidth
                            source: cards.button?.model.decoration
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: card.title
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                        }
                        PC3.ToolButton {
                            id: close
                            opacity: pick.containsMouse || hovered || activeFocus ? 1 : 0
                            icon.name: "window-close-symbolic"
                            text: i18nd("plasma_applet_org.kde.plasma.taskmanager", "Close")
                            display: PC3.AbstractButton.IconOnly
                            implicitWidth: Kirigami.Units.iconSizes.smallMedium
                            implicitHeight: implicitWidth
                            onClicked: cards.windows.requestClose(card.at)
                        }
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Kirigami.Icon {
                            anchors.centerIn: parent
                            visible: !video.ready
                            width: Kirigami.Units.iconSizes.huge
                            height: width
                            opacity: 0.6
                            source: cards.button?.model.decoration
                        }
                        PipeWire.PipeWireSourceItem {
                            id: video
                            anchors.fill: parent
                            // Shown before it is ready: a hidden one never starts.
                            visible: nodeId > 0 && !card.minimized
                            nodeId: request.nodeId
                        }
                        TaskManager.ScreencastingRequest {
                            id: request
                            uuid: cards.live && !card.minimized && card.ids.length > 0 ? String(card.ids[0]) : ""
                        }
                    }
                }
            }
        }
    }
}
