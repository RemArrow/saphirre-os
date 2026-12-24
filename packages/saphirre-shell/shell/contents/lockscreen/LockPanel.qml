/*
    Based on Breeze's SessionManagementScreen.
    SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>

    SPDX-License-Identifier: LGPL-2.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.breeze.components
import org.kde.kirigami as Kirigami
import org.kde.plasma.clock as PlasmaClock
import org.kde.plasma.components as PlasmaComponents
import Saphirre.Desktop

FocusScope {
    id: panel

    property alias notificationMessage: message.text
    property alias actionItems: actions.children
    property alias userListModel: usersView.model
    property alias userList: usersView
    property Item authenticationTypeItem
    default property alias fields: prompts.data
    signal userSelected()

    function playHighlightAnimation() {
        pulse.restart()
        message.Accessible.announce(message.text, Accessible.Assertive)
    }

    readonly property int unit: Kirigami.Units.gridUnit

    Facet {
        id: card
        anchors.centerIn: parent
        width: Math.min(panel.width - panel.unit, panel.unit * 23)
        height: Math.min(panel.height, column.implicitHeight + panel.unit * 2)
        color: Rice.surface
        borderColor: Rice.line
        borderWidth: Rice.border
        size: Rice.size
    }

    Rectangle {
        anchors.top: card.top
        anchors.horizontalCenter: card.horizontalCenter
        width: panel.unit * 4
        height: Kirigami.Units.smallSpacing
        color: Rice.accent
    }

    Flickable {
        id: scroll
        anchors.fill: card
        anchors.margins: panel.unit
        contentWidth: width
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        PlasmaComponents.ScrollBar.vertical: PlasmaComponents.ScrollBar {}

        // Keep keyboard focus in view with large fonts or a tall PAM message.
        function revealFocus() {
            const item = Window.window?.activeFocusItem
            if (!item || !panel.activeFocus || contentHeight <= height) {
                return
            }
            const y = item.mapToItem(column, 0, 0).y
            contentY = Math.max(0, Math.min(y, Math.max(contentY, y + item.height - height)))
        }
        onContentHeightChanged: Qt.callLater(revealFocus)
        onHeightChanged: Qt.callLater(revealFocus)
        Connections {
            target: scroll.Window.window
            function onActiveFocusItemChanged() { scroll.revealFocus() }
        }

        ColumnLayout {
            id: column
            width: scroll.width
            spacing: Kirigami.Units.largeSpacing

            PlasmaComponents.Label {
                Layout.fillWidth: true
                color: Rice.muted
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                visible: config.alwaysShowClock
                text: Qt.formatDate(timeSource.dateTime, Qt.locale(), Locale.LongFormat)
                    + "  ·  " + Qt.formatTime(timeSource.dateTime, Qt.locale(), Locale.ShortFormat)

                PlasmaClock.Clock {
                    id: timeSource
                    trackSeconds: Qt.locale().timeFormat(Locale.ShortFormat).includes("s")
                }
            }

            UserList {
                id: usersView
                Layout.fillWidth: true
                Layout.bottomMargin: Kirigami.Units.largeSpacing
                visible: panel.height >= panel.unit * 24
                onUserSelected: panel.userSelected()
            }

            PlasmaComponents.Label {
                visible: !usersView.visible
                Layout.fillWidth: true
                text: usersView.selectedUser
                textFormat: Text.PlainText
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                font.bold: true
            }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                visible: panel.authenticationTypeItem !== null
                children: [panel.authenticationTypeItem]
            }

            PlasmaComponents.Label {
                id: message
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                visible: text.length > 0
                color: Kirigami.Theme.negativeTextColor
                onTextChanged: if (message.text) message.Accessible.announce(message.text, Accessible.Assertive)

                SequentialAnimation {
                    id: pulse
                    NumberAnimation { target: message; property: "opacity"; to: 0.5; duration: Rice.fast }
                    NumberAnimation { target: message; property: "opacity"; to: 1; duration: Rice.fast }
                }
            }

            ColumnLayout {
                id: prompts
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
            }

            GridLayout {
                id: actions
                Layout.fillWidth: true
                columns: Math.max(1, Math.floor(scroll.width / (panel.unit * 6)))
                uniformCellWidths: true
                columnSpacing: Kirigami.Units.smallSpacing
                rowSpacing: columnSpacing
            }
        }
    }
}
