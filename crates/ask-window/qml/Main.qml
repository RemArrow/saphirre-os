// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.Ask

Kirigami.AbstractApplicationWindow {
    id: root

    readonly property var ask: JSON.parse(Talk.ask)
    readonly property int fitting: column.implicitHeight + 2 * column.anchors.margins

    readonly property bool fits: !ask.pattern || (password.text.length > 0 && password.acceptableInput)

    function accept() {
        if (fits) {
            Talk.reply(password.text, keep.visible && keep.checked)
        }
    }

    title: ask.title
    width: Kirigami.Units.gridUnit * 28
    height: fitting
    minimumWidth: width
    maximumWidth: width
    minimumHeight: fitting
    maximumHeight: fitting
    onFittingChanged: height = fitting

    Component.onCompleted: show()
    onClosing: Talk.cancel()
    onActiveChanged: if (active) {
        password.forceActiveFocus()
    }

    Connections {
        target: Talk
        function onWanted() {
            root.raise()
            root.requestActivate()
        }
    }

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: Talk.cancel()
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
                fallback: "dialog-password"
            }

            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    Layout.fillWidth: true
                    text: root.ask.text
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                }

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing

                    QQC2.Label {
                        text: root.ask.label
                        textFormat: Text.PlainText
                    }

                    Kirigami.PasswordField {
                        id: password

                        Layout.fillWidth: true
                        Accessible.name: root.ask.label
                        focus: true
                        text: root.ask.password
                        showPassword: root.ask.open
                        validator: RegularExpressionValidator {
                            regularExpression: new RegExp(root.ask.pattern || "[^]*")
                        }
                        onAccepted: root.accept()
                    }
                }

                QQC2.CheckBox {
                    id: keep

                    text: root.ask.keep
                    checked: root.ask.kept
                    visible: text.length > 0
                }
            }
        }

        QQC2.DialogButtonBox {
            id: buttons

            Layout.fillWidth: true
            padding: 0
            standardButtons: QQC2.DialogButtonBox.Ok | QQC2.DialogButtonBox.Cancel
            Component.onCompleted: standardButton(QQC2.DialogButtonBox.Ok).enabled = Qt.binding(() => root.fits)
            onAccepted: root.accept()
            onRejected: Talk.cancel()
        }
    }
}
