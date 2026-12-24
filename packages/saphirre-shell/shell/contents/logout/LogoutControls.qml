/*
    SPDX-FileCopyrightText: 2014 Aleix Pol Gonzalez <aleixpol@blue-systems.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

import QtQuick
import QtQuick.Layouts

import org.kde.plasma.components as PlasmaComponents
import org.kde.coreaddons as KCoreAddons
import org.kde.kirigami as Kirigami

import Saphirre.Desktop

import org.kde.plasma.private.sessions

Item {
    id: controls
    Kirigami.Theme.inherit: false
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    anchors.fill: parent

    readonly property var hostRoot: parent
    readonly property bool showAllOptions: sdtype === ShutdownType.ShutdownTypeDefault
    // Programs that block shutting down. Plasma before 6.9 doesn't list them.
    readonly property bool shutdownInhibited: maysd && typeof shutdownInhibitors !== "undefined" && shutdownInhibitors.length > 0

    opacity: 0
    onHostRootChanged: fadeIn.restart()

    NumberAnimation {
        id: fadeIn
        target: controls
        property: "opacity"
        from: 0
        to: 1
        duration: Rice.slow
        easing.type: Easing.InOutQuad
    }

    KCoreAddons.KUser {
        id: kuser
    }

    // For showing an "other users are logged in" hint
    SessionsModel {
        id: otherSessionsModel

        // In case the default values ever change
        includeUnusedSessions: false
        includeOwnSession: false
    }

    readonly property int unit: Kirigami.Units.gridUnit
    readonly property int padding: Math.round(unit * 1.5)

    Facet {
        id: card
        anchors.centerIn: parent
        width: Math.min(controls.width - controls.unit,
                        Math.max(controls.unit * 20, logoutButtonsRow.columns * controls.unit * 7)
                        + controls.padding * 2)
        height: Math.min(controls.height - controls.unit, column.implicitHeight + controls.padding * 2)
        color: Rice.surface
        borderColor: Rice.line
        borderWidth: Rice.border
        size: Rice.size
    }

    Rectangle {
        anchors.top: card.top
        anchors.horizontalCenter: card.horizontalCenter
        width: controls.hostRoot.countingDown
            ? (card.width - 2 * controls.padding) * controls.hostRoot.remainingTime / controls.hostRoot.timeout
            : controls.unit * 4
        height: Kirigami.Units.smallSpacing
        color: Rice.accent
        Behavior on width { NumberAnimation { duration: Rice.slow } }
    }

    Flickable {
        id: scroll
        anchors.fill: card
        anchors.margins: controls.padding
        contentWidth: width
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        PlasmaComponents.ScrollBar.vertical: PlasmaComponents.ScrollBar {}

        Connections {
            target: scroll.Window.window
            function onActiveFocusItemChanged() {
                const item = scroll.Window.window.activeFocusItem
                if (item && item.parent === logoutButtonsRow && scroll.contentHeight > scroll.height) {
                    const y = item.mapToItem(column, 0, 0).y
                    scroll.contentY = Math.max(0, Math.min(y, Math.max(scroll.contentY, y + item.height - scroll.height)))
                }
            }
        }

        ColumnLayout {
            id: column
            width: scroll.width
            spacing: Kirigami.Units.largeSpacing

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: scroll.width
                Layout.fillWidth: false
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    implicitWidth: Kirigami.Units.iconSizes.large
                    implicitHeight: implicitWidth
                    source: kuser.faceIconUrl.toString() || "user-identity"
                    fallback: "user-identity"
                }

                PlasmaComponents.Label {
                    Layout.fillWidth: true
                    font.pointSize: Kirigami.Theme.defaultFont.pointSize + 5
                    font.weight: Font.DemiBold
                    text: kuser.fullName || kuser.loginName
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                visible: !controls.showAllOptions && !controls.hostRoot.shutdownBlocked
                Accessible.ignored: !controls.hostRoot.countingDown
                // Keep space reserved when a key stops the countdown.
                opacity: controls.hostRoot.countingDown ? 1 : 0
                Behavior on opacity {
                    PropertyAnimation {
                        duration: Rice.slow
                        easing.type: Easing.InOutQuad
                    }
                }
                text: {
                    switch (sdtype) {
                        case ShutdownType.ShutdownTypeReboot:
                            return softwareUpdatePending ? i18ndp("plasma_shell_org.kde.plasma.desktop", "Installing software updates and restarting in 1 second", "Installing software updates and restarting in %1 seconds", controls.hostRoot.remainingTime)
                            : i18ndp("plasma_shell_org.kde.plasma.desktop", "Restarting in 1 second", "Restarting in %1 seconds", controls.hostRoot.remainingTime);
                        case ShutdownType.ShutdownTypeNone:
                            return i18ndp("plasma_shell_org.kde.plasma.desktop", "Logging out in 1 second", "Logging out in %1 seconds", controls.hostRoot.remainingTime);
                        case ShutdownType.ShutdownTypeHalt:
                        default:
                            return softwareUpdatePending ? i18ndp("plasma_shell_org.kde.plasma.desktop", "Installing software updates and shutting down in 1 second", "Installing software updates and shutting down in %1 seconds", controls.hostRoot.remainingTime)
                            : i18ndp("plasma_shell_org.kde.plasma.desktop", "Shutting down in 1 second", "Shutting down in %1 seconds", controls.hostRoot.remainingTime);
                    }
                }
                textFormat: Text.PlainText
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Rice.muted
                text: i18ndp("plasma_shell_org.kde.plasma.desktop",
                             "One other user is currently logged in. If the computer is shut down or restarted, that user may lose work.",
                             "%1 other users are currently logged in. If the computer is shut down or restarted, those users may lose work.",
                             otherSessionsModel.count)
                textFormat: Text.PlainText
                visible: otherSessionsModel.count > 0 && !controls.shutdownInhibited && (sdtype !== ShutdownType.ShutdownTypeNone || controls.showAllOptions)
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Rice.muted
                // Context property provided by the logout greeter.
                text: typeof shutdownInhibitorsText !== "undefined" ? shutdownInhibitorsText : ""
                textFormat: Text.PlainText
                visible: controls.shutdownInhibited && (sdtype !== ShutdownType.ShutdownTypeNone || controls.showAllOptions)
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Rice.muted
                text: {
                    if (isUefi) {
                        return i18nd("plasma_shell_org.kde.plasma.desktop", "When restarted, the computer will enter UEFI firmware settings.");
                    } else {
                        return i18nd("plasma_shell_org.kde.plasma.desktop", "When restarted, the computer will enter the firmware setup screen.");
                    }
                }
                textFormat: Text.PlainText
                visible: rebootToFirmwareSetup && !controls.shutdownInhibited
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Rice.muted
                text: i18nd("plasma_shell_org.kde.plasma.desktop", "When restarted, the computer will enter the boot loader menu.")
                textFormat: Text.PlainText
                visible: rebootToBootLoaderMenu && !controls.shutdownInhibited
            }

            PlasmaComponents.Label {
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                Layout.alignment: Qt.AlignHCenter
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: Rice.muted
                text: i18ndc("plasma_shell_org.kde.plasma.desktop", "%1 is a boot loader entry", "When restarted, the computer will switch to %1.", rebootToBootLoaderEntry)
                textFormat: Text.PlainText
                visible: rebootToBootLoaderEntry != "" && !controls.shutdownInhibited
            }

            GridLayout {
                id: logoutButtonsRow

                readonly property int spacing: Kirigami.Units.largeSpacing
                rowSpacing: spacing
                columnSpacing: spacing

                Layout.topMargin: Kirigami.Units.largeSpacing
                Layout.fillWidth: true
                uniformCellWidths: true
                uniformCellHeights: true
                Layout.alignment: Qt.AlignHCenter

                readonly property int buttonCount: Math.max(1, visibleChildren.length)
                readonly property int capacity: Math.max(1, Math.floor((controls.width - controls.unit - controls.padding * 2) / (controls.unit * 7)))
                columns: Math.ceil(buttonCount / Math.ceil(buttonCount / capacity))

                LogoutButton {
                    id: suspendButton
                    objectName: "suspendButton"
                    icon.name: "system-suspend"
                    text: controls.showAllOptions ? i18ndc("plasma_shell_org.kde.plasma.desktop", "Suspend to RAM", "Slee&p")
                                              : i18ndc("plasma_shell_org.kde.plasma.desktop", "Suspend to RAM", "Slee&p Now")
                    onClicked: controls.hostRoot.sleepRequested()
                    KeyNavigation.left: cancelButton
                    KeyNavigation.right: hibernateButton
                    visible: spdMethods.SuspendState && controls.showAllOptions
                }
                LogoutButton {
                    id: hibernateButton
                    objectName: "hibernateButton"
                    icon.name: "system-suspend-hibernate"
                    text: controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Hibernate")
                                              : i18nd("plasma_shell_org.kde.plasma.desktop", "&Hibernate Now")
                    onClicked: controls.hostRoot.hibernateRequested()
                    KeyNavigation.left: suspendButton
                    KeyNavigation.right: rebootButton
                    visible: spdMethods.HibernateState && controls.showAllOptions
                }
                LogoutButton {
                    id: rebootButton
                    objectName: "rebootButton"
                    icon.name: softwareUpdatePending ? "system-reboot-update" : "system-reboot"
                    text: {
                        if (softwareUpdatePending) {
                            return i18ndc("plasma_shell_org.kde.plasma.desktop", "@action:button Keep short", "Install Updates and Restart")
                        } else {
                            return controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Restart")
                                                       : i18nd("plasma_shell_org.kde.plasma.desktop", "&Restart Now")
                        }
                    }
                    onClicked: {
                        if (softwareUpdatePending) {
                            controls.hostRoot.rebootUpdateRequested();
                        } else {
                            controls.hostRoot.rebootRequested();
                        }
                    }
                    KeyNavigation.left: hibernateButton
                    KeyNavigation.right: rebootWithoutUpdatesButton
                    focus: sdtype === ShutdownType.ShutdownTypeReboot && !controls.shutdownInhibited
                    visible: maysd && !controls.shutdownInhibited && (sdtype === ShutdownType.ShutdownTypeReboot || controls.showAllOptions)
                }
                LogoutButton {
                    id: rebootWithoutUpdatesButton
                    objectName: "rebootWithoutUpdatesButton"
                    icon.name: "system-reboot"
                    text: controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Restart")
                                              : i18nd("plasma_shell_org.kde.plasma.desktop", "&Restart Now")
                    onClicked: {
                        controls.hostRoot.rebootRequested();
                    }
                    KeyNavigation.left: rebootButton
                    KeyNavigation.right: shutdownButton
                    visible: maysd && !controls.shutdownInhibited && softwareUpdatePending && (sdtype === ShutdownType.ShutdownTypeReboot || controls.showAllOptions)
                }
                LogoutButton {
                    id: shutdownButton
                    objectName: "shutdownButton"
                    icon.name: softwareUpdatePending ? "system-shutdown-update" : "system-shutdown"
                    text: {
                        if (softwareUpdatePending) {
                            return i18ndc("plasma_shell_org.kde.plasma.desktop", "@action:button Keep short", "Install Updates and Shut Down")
                        } else {
                            return controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Shut Down")
                                                       : i18nd("plasma_shell_org.kde.plasma.desktop", "&Shut Down Now")
                        }
                    }
                    onClicked: {
                        if (softwareUpdatePending) {
                            controls.hostRoot.haltUpdateRequested();
                        } else {
                            controls.hostRoot.haltRequested();
                        }
                    }
                    KeyNavigation.left: rebootWithoutUpdatesButton
                    KeyNavigation.right: shutdownWithoutUpdatesButton
                    focus: (sdtype === ShutdownType.ShutdownTypeHalt || controls.showAllOptions) && !controls.shutdownInhibited
                    visible: maysd && !controls.shutdownInhibited && (sdtype === ShutdownType.ShutdownTypeHalt || controls.showAllOptions)
                }
                LogoutButton {
                    id: shutdownWithoutUpdatesButton
                    objectName: "shutdownWithoutUpdatesButton"
                    icon.name: "system-shutdown"
                    text: controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Shut Down")
                                              : i18nd("plasma_shell_org.kde.plasma.desktop", "&Shut Down Now")
                    onClicked: {
                        controls.hostRoot.haltRequested();
                    }
                    KeyNavigation.left: shutdownButton
                    KeyNavigation.right: logoutButton
                    focus: (sdtype === ShutdownType.ShutdownTypeHalt || controls.showAllOptions) && !controls.shutdownInhibited
                    visible: maysd && !controls.shutdownInhibited && softwareUpdatePending && (sdtype === ShutdownType.ShutdownTypeHalt || controls.showAllOptions)
                }
                LogoutButton {
                    id: logoutButton
                    objectName: "logoutButton"
                    icon.name: "system-log-out"
                    text: controls.showAllOptions ? i18nd("plasma_shell_org.kde.plasma.desktop", "&Log Out")
                                              : i18nd("plasma_shell_org.kde.plasma.desktop", "&Log Out Now")
                    onClicked: controls.hostRoot.logoutRequested()
                    KeyNavigation.left: shutdownWithoutUpdatesButton
                    KeyNavigation.right: cancelButton
                    focus: sdtype === ShutdownType.ShutdownTypeNone || (controls.showAllOptions && controls.shutdownInhibited)
                    visible: canLogout && (sdtype === ShutdownType.ShutdownTypeNone || controls.showAllOptions)
                }
                LogoutButton {
                    id: cancelButton
                    objectName: "cancelButton"
                    icon.name: "dialog-cancel"
                    text: i18nd("plasma_shell_org.kde.plasma.desktop", "&Cancel")
                    onClicked: controls.hostRoot.cancelRequested()
                    KeyNavigation.left: logoutButton
                    KeyNavigation.right: suspendButton
                    focus: controls.shutdownInhibited && (sdtype === ShutdownType.ShutdownTypeHalt || sdtype === ShutdownType.ShutdownTypeReboot)
                }
            }
        }
    }
}
