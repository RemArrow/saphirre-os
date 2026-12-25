// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQml.Models
import org.kde.kirigami as Kirigami
import org.kde.pipewire as PipeWire
import org.kde.plasma.components as PC3
import org.kde.plasma.plasmoid
import org.kde.taskmanager as TaskManager
import Saphirre.Desktop

// Live pictures of the windows behind a button. Shown in a tooltip, and by WindowGroup.
FocusScope {
    id: cards

    required property TaskManager.TasksModel windows
    property Item button: null
    // Chosen with the keyboard, in a group.
    property bool choosing: false
    property int current: -1
    signal done

    // Only then are pictures asked for.
    readonly property bool live: visible && (Window.window?.visible ?? false)
    readonly property bool group: button?.model.IsGroupParent ?? false
    readonly property int count: group ? button.model.ChildCount : button ? 1 : 0
    readonly property int card: Kirigami.Units.gridUnit * 13
    readonly property int tall: Kirigami.Units.gridUnit * 9
    readonly property int fit: Math.max(1, Math.floor((button?.Screen.width ?? 1280) * 0.9 / card))
    readonly property int rows: Math.max(1, Math.min(Math.ceil(count / fit), Math.floor((button?.Screen.height ?? 720) * 0.75 / tall)))

    implicitWidth: Math.max(1, Math.min(count, fit)) * card
    implicitHeight: rows * tall
    Layout.minimumWidth: implicitWidth
    Layout.maximumWidth: implicitWidth
    Layout.minimumHeight: implicitHeight
    Layout.maximumHeight: implicitHeight

    // Screen readers follow the focus.
    function show(at: int) {
        current = Math.max(0, Math.min(count - 1, at));
        const card = several.itemAt(current);
        if (choosing && card) {
            card.forceActiveFocus(Qt.TabFocusReason);
            view.contentY = Math.max(card.y + card.height - view.height, Math.min(view.contentY, card.y));
        }
    }
    onCountChanged: if (choosing && current >= count) show(count - 1)
    onLiveChanged: if (live && choosing) Qt.callLater(show, current)

    Keys.onPressed: event => {
        const step = { [Qt.Key_Left]: LayoutMirroring.enabled ? 1 : -1, [Qt.Key_Right]: LayoutMirroring.enabled ? -1 : 1, [Qt.Key_Up]: -fit, [Qt.Key_Down]: fit }[event.key];
        const card = several.itemAt(current);
        if (step) {
            show(current + step);
        } else if (event.key === Qt.Key_Escape) {
            done();
        } else if (card && [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(event.key)) {
            card.activate();
        } else if (card && event.key === Qt.Key_Delete) {
            card.close();
        } else {
            return;
        }
        event.accepted = true;
    }

    Flickable {
        id: view
        anchors.fill: parent
        contentHeight: grid.height
        interactive: contentHeight > height
        clip: interactive
        boundsBehavior: Flickable.StopAtBounds
        PC3.ScrollBar.vertical: PC3.ScrollBar {}
        Grid {
            id: grid
            columns: cards.fit
            Repeater {
                id: several
                model: DelegateModel {
                    model: cards.live && cards.group ? cards.windows : null
                    rootIndex: cards.group ? cards.windows.makeModelIndex(cards.button.index) : undefined
                    delegate: Card {
                        required property var model
                        required property int index
                        info: model
                        place: index
                    }
                }
            }
            Repeater {
                model: cards.live && cards.button && !cards.group ? 1 : 0
                Card { info: cards.button.model; place: -1 }
            }
        }
    }

    component Card: Item {
        id: card
        // The window's own values, which stay right while others come and go.
        required property var info
        // In the group, or -1.
        required property int place
        readonly property var ids: info.WinIdList ?? []
        readonly property bool chosen: cards.choosing && place === cards.current

        width: cards.card
        height: cards.tall
        Accessible.role: Accessible.Button
        Accessible.name: title.text
        Accessible.focusable: true
        Accessible.focused: activeFocus
        Accessible.onPressAction: activate()

        function at(): var {
            return place < 0 ? cards.button.at() : cards.windows.makeModelIndex(cards.button.index, place);
        }
        function activate() {
            cards.windows.requestActivate(at());
            cards.done();
        }
        function close() {
            cards.windows.requestClose(at());
        }

        Facet {
            anchors { fill: parent; margins: 3 }
            color: card.info.IsActive || card.chosen ? Rice.selected : pick.containsMouse || cross.hovered ? Rice.raised : Qt.alpha(Rice.raised, 0)
            borderWidth: (cards.choosing ? card.chosen : card.info.IsActive) ? Math.max(1, Rice.border) : 0
            borderColor: Rice.focusColor
        }
        MouseArea {
            id: pick
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.MiddleButton
            onClicked: event => event.button === Qt.MiddleButton ? card.close() : card.activate()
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
                    source: card.info.decoration
                }
                PC3.Label {
                    id: title
                    Layout.fillWidth: true
                    text: card.info.display ?? ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }
                PC3.ToolButton {
                    id: cross
                    opacity: pick.containsMouse || hovered || activeFocus ? 1 : 0
                    icon.name: "window-close-symbolic"
                    text: i18ndc("plasma_shell_org.kde.plasma.desktop", "@action:button Close window", "Close")
                    display: PC3.AbstractButton.IconOnly
                    implicitWidth: Kirigami.Units.iconSizes.smallMedium
                    implicitHeight: implicitWidth
                    onClicked: card.close()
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
                    source: card.info.decoration
                }
                PipeWire.PipeWireSourceItem {
                    id: video
                    anchors.fill: parent
                    // Shown before it is ready: a hidden one never starts.
                    visible: nodeId > 0 && !card.info.IsMinimized
                    nodeId: request.nodeId
                }
                TaskManager.ScreencastingRequest {
                    id: request
                    uuid: cards.live && Plasmoid.configuration.previews && !card.info.IsMinimized && card.ids.length > 0 ? String(card.ids[0]) : ""
                }
            }
        }
    }
}
