/*
    Based on Breeze's SessionManagementScreen.
    SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>

    SPDX-License-Identifier: LGPL-2.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.clock as PlasmaClock
import org.kde.plasma.components as PlasmaComponents

// Who somebody is, and what they type to show it: the card in the middle of the lock screen and of the login screen.
FocusScope {
    id: panel

    property alias notificationMessage: message.text
    property alias actionItems: actions.children
    property alias userListModel: usersView.model
    property alias userList: usersView
    property Item authenticationTypeItem
    property bool showsClock: true
    property bool showsUsers: true
    default property alias fields: prompts.data
    signal userSelected()

    function playHighlightAnimation() {
        pulse.restart()
        message.Accessible.announce(message.text, Accessible.Assertive)
    }

    readonly property int unit: Kirigami.Units.gridUnit
    // What has the focus gets a ring, which must not be cut off at the sides.
    readonly property int ring: Kirigami.Units.largeSpacing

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
        anchors.margins: panel.unit - panel.ring
        contentWidth: width
        contentHeight: column.implicitHeight + panel.ring * 2
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        PlasmaComponents.ScrollBar.vertical: PlasmaComponents.ScrollBar {}

        // Keep keyboard focus in view with large fonts or a tall PAM message.
        function revealFocus() {
            const item = Window.window?.activeFocusItem
            if (!item || !panel.activeFocus || contentHeight <= height) {
                return
            }
            const y = item.mapToItem(contentItem, 0, 0).y - panel.ring
            contentY = Math.max(0, Math.min(y, Math.max(contentY, y + item.height + panel.ring * 2 - height)))
        }
        onContentHeightChanged: Qt.callLater(revealFocus)
        onHeightChanged: Qt.callLater(revealFocus)
        Connections {
            target: scroll.Window.window
            function onActiveFocusItemChanged() { scroll.revealFocus() }
        }

        ColumnLayout {
            id: column
            x: panel.ring
            y: panel.ring
            width: scroll.width - panel.ring * 2
            spacing: Kirigami.Units.largeSpacing

            PlasmaComponents.Label {
                Layout.fillWidth: true
                color: Rice.muted
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                visible: panel.showsClock
                text: Qt.formatDate(timeSource.dateTime, Qt.locale(), Locale.LongFormat)
                    + "  ·  " + Qt.formatTime(timeSource.dateTime, Qt.locale(), Locale.ShortFormat)

                PlasmaClock.Clock {
                    id: timeSource
                    trackSeconds: Qt.locale().timeFormat(Locale.ShortFormat).includes("s")
                }
            }

            People {
                id: usersView
                Layout.fillWidth: true
                Layout.bottomMargin: Kirigami.Units.largeSpacing
                visible: panel.showsUsers && panel.height >= panel.unit * 24
                onUserSelected: panel.userSelected()
            }

            PlasmaComponents.Label {
                visible: panel.showsUsers && !usersView.visible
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
                // The last row doesn't get only one of them if there is another way.
                columns: {
                    const most = Math.max(1, Math.floor(width / (panel.unit * 6)));
                    const all = Array.from(children).filter(c => c.visible).length;
                    return all === most + 1 ? Math.ceil(all / 2) : most;
                }
                uniformCellWidths: true
                columnSpacing: Kirigami.Units.smallSpacing
                rowSpacing: columnSpacing
            }
        }
    }
}
