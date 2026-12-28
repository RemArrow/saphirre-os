// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.FacetWindows

Kirigami.AbstractApplicationWindow {
    id: root

    readonly property var ask: JSON.parse(Talk.ask)
    readonly property int fitting: column.implicitHeight + 2 * column.anchors.margins

    LayoutMirroring.enabled: Application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    title: ask.title
    // Nobody can do anything else with a program that doesn't answer.
    modality: ask.busy ? Qt.ApplicationModal : Qt.NonModal
    flags: Qt.Dialog
    // X has to know whose window it is before it's there.
    visible: false
    width: Kirigami.Units.gridUnit * 28
    height: fitting
    minimumWidth: width
    maximumWidth: width
    minimumHeight: fitting
    maximumHeight: fitting
    onFittingChanged: height = fitting

    Component.onCompleted: {
        Talk.begin(root)
        show()
        requestActivate()
    }
    onClosing: Talk.leave(false)

    Connections {
        target: Talk
        function onForbidden() {
            Talk.ask_for_password(root)
        }
    }

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: root.close()
    }

    Kirigami.Separator {
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
        }
    }

    ColumnLayout {
        id: column

        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            margins: Kirigami.Units.gridUnit
        }
        spacing: Kirigami.Units.gridUnit

        RowLayout {
            spacing: Kirigami.Units.gridUnit

            Kirigami.Icon {
                Layout.alignment: Qt.AlignTop
                Layout.preferredWidth: Kirigami.Units.iconSizes.huge
                Layout.preferredHeight: Kirigami.Units.iconSizes.huge
                source: root.ask.icon
                fallback: "application-x-executable"

                Kirigami.Icon {
                    anchors {
                        right: parent.right
                        bottom: parent.bottom
                    }
                    width: Kirigami.Units.iconSizes.smallMedium
                    height: width
                    visible: root.ask.has_warning
                    source: "emblem-warning"
                    fallback: "emblem-important"
                }
            }

            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing

                Repeater {
                    model: root.ask.text

                    QQC2.Label {
                        required property var modelData

                        Layout.fillWidth: true
                        text: modelData.text
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font.bold: modelData.is_strong
                    }
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    text: Talk.problem
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.negativeTextColor
                    visible: text.length > 0
                }

                QQC2.CheckBox {
                    id: remember

                    text: root.ask.remember
                    visible: text.length > 0
                }

                Repeater {
                    model: details.is_open ? root.ask.facts : []

                    Kirigami.SelectableLabel {
                        required property string modelData

                        Layout.fillWidth: true
                        text: modelData
                        textFormat: Text.PlainText
                    }
                }
            }
        }

        RowLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Button {
                id: details

                // "checkable" only works with the mouse: the key of a button doesn't check it.
                property bool is_open: false

                text: root.ask.details
                icon.name: "documentinfo"
                down: pressed || is_open
                visible: text.length > 0
                onClicked: is_open = !is_open
            }

            Item {
                Layout.fillWidth: true
            }

            QQC2.BusyIndicator {
                Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                visible: Talk.busy
                running: visible
            }

            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 14
                text: root.ask.busy
                textFormat: Text.PlainText
                elide: Text.ElideRight
                visible: Talk.busy
            }

            Repeater {
                model: root.ask.buttons

                QQC2.Button {
                    required property var modelData

                    function press() {
                        modelData.is_usual ? Talk.leave(remember.checked) : Talk.act()
                    }

                    Layout.maximumWidth: Kirigami.Units.gridUnit * 14
                    text: modelData.text
                    icon.name: modelData.icon
                    visible: modelData.is_usual || !Talk.busy
                    enabled: !Talk.busy
                    focus: modelData.is_usual
                    onClicked: press()
                    Keys.onReturnPressed: press()
                    Keys.onEnterPressed: press()
                }
            }
        }
    }
}
