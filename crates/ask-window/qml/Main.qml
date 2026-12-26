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

    readonly property var texts: Array.from({length: fields.count}, (_, i) => fields.itemAt(i)?.text ?? "")
    readonly property bool fits: ask.fields.every((f, i) => (!f.pattern || (texts[i] && fields.itemAt(i).acceptableInput)) && (!f.again || texts[i] === texts[i - 1]))

    // The one that somebody types in, at first the first one without a text
    property Item current: null

    function accept() {
        if (fits) {
            Talk.reply(JSON.stringify(texts), keep.visible && keep.checked)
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

    Component.onCompleted: {
        current = fields.itemAt(Math.max(0, ask.fields.findIndex(f => !f.text)))
        show()
    }
    onClosing: Talk.cancel()
    onActiveChanged: if (active) {
        current.forceActiveFocus()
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

                GridLayout {
                    columnSpacing: Kirigami.Units.smallSpacing
                    rowSpacing: Kirigami.Units.smallSpacing

                    Repeater {
                        model: root.ask.fields

                        QQC2.Label {
                            required property var modelData
                            required property int index

                            Layout.row: index
                            Layout.column: 0
                            text: modelData.label
                            textFormat: Text.PlainText
                        }
                    }

                    Repeater {
                        id: fields

                        model: root.ask.fields

                        Kirigami.PasswordField {
                            required property var modelData
                            required property int index

                            Layout.row: index
                            Layout.column: 1
                            Layout.fillWidth: true
                            Accessible.name: modelData.label
                            text: modelData.text
                            showPassword: modelData.open
                            validator: RegularExpressionValidator {
                                regularExpression: new RegExp(modelData.pattern || "[\\s\\S]*")
                            }
                            onActiveFocusChanged: if (activeFocus) {
                                root.current = this
                            }
                            // On to the next one, if something is missing
                            onAccepted: root.fits ? root.accept() : (fields.itemAt(index + 1) ?? fields.itemAt(0)).forceActiveFocus(Qt.TabFocusReason)
                            // Not to the button that shows the password. Shift and Tab goes there.
                            Keys.onTabPressed: event => {
                                const next = fields.itemAt(index + 1);
                                event.accepted = next !== null;
                                next?.forceActiveFocus(Qt.TabFocusReason);
                            }
                        }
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
