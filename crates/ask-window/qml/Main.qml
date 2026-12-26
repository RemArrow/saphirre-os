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
    readonly property bool fits: without.checked || ask.fields.every((f, i) => (!f.pattern || (texts[i] && fields.itemAt(i).acceptableInput)) && (!f.again || texts[i] === texts[i - 1]))

    // The one that somebody types in, at first the first one without a text, or the last one
    property Item current: null

    // The next field that people can change
    function after(index: int): Item {
        const next = ask.fields.findIndex((f, i) => i > index && !f.fixed)
        return next < 0 ? null : fields.itemAt(next)
    }

    // What is in it goes when somebody types.
    function goTo(field: Item) {
        field.forceActiveFocus(Qt.TabFocusReason)
        field.selectAll()
    }

    function accept() {
        if (fits) {
            Talk.reply(JSON.stringify(texts), keep.visible && keep.checked, without.checked)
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
        const empty = ask.fields.findIndex(f => !f.text && !f.fixed)
        current = fields.itemAt(empty < 0 ? fields.count - 1 : empty) ?? buttons.standardButton(ask.careful ? QQC2.DialogButtonBox.Cancel : QQC2.DialogButtonBox.Ok)
        current.selectAll?.()
        show()
    }
    onClosing: Talk.cancel()
    onActiveChanged: if (active) {
        current?.forceActiveFocus(ask.fields.length > 0 ? Qt.OtherFocusReason : Qt.TabFocusReason)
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

                QQC2.CheckBox {
                    id: without

                    Layout.fillWidth: true
                    text: root.ask.without
                    checked: text.length > 0 && root.ask.is_without
                    visible: text.length > 0
                }

                GridLayout {
                    visible: root.ask.fields.length > 0
                    enabled: !without.checked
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
                        model: root.ask.fields.map((f, i) => ({f, i})).filter(({f}) => f.again && f.hint)

                        // It has its place from the start, so that nothing moves.
                        QQC2.Label {
                            required property var modelData
                            readonly property string wanted: root.texts[modelData.i - 1] ?? ""
                            readonly property bool differs: !wanted.startsWith(root.texts[modelData.i] ?? "")

                            Layout.row: root.ask.fields.length
                            Layout.column: 1
                            Layout.fillWidth: true
                            text: modelData.f.hint
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            color: Kirigami.Theme.negativeTextColor
                            opacity: differs ? 1 : 0
                            Accessible.ignored: !differs
                        }
                    }

                    Repeater {
                        id: fields

                        model: root.ask.fields

                        Kirigami.PasswordField {
                            id: field

                            required property var modelData
                            required property int index
                            readonly property Kirigami.Action pick: Kirigami.Action {
                                icon.name: "arrow-down"
                                text: field.modelData.label
                                onTriggered: names.popup(field, 0, field.height)
                            }

                            Layout.row: index
                            Layout.column: 1
                            Layout.fillWidth: true
                            Accessible.name: modelData.label
                            // Otherwise, a very long one loses its end.
                            maximumLength: 0x7fffffff
                            text: modelData.text
                            showPassword: modelData.open
                            readOnly: modelData.fixed
                            placeholderText: ""
                            // Only passwords can be shown and hidden.
                            Component.onCompleted: if (modelData.open) {
                                rightActions = modelData.choices.length > 0 ? [pick] : []
                            }
                            QQC2.ToolTip.text: modelData.hint
                            QQC2.ToolTip.visible: modelData.hint.length > 0 && !modelData.again && hovered
                            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                            validator: RegularExpressionValidator {
                                regularExpression: new RegExp(modelData.pattern || "[\\s\\S]*")
                            }
                            onActiveFocusChanged: if (activeFocus) {
                                root.current = this
                            }
                            // On to the next one, if something is missing
                            onAccepted: root.fits ? root.accept() : root.goTo(root.after(index) ?? root.after(-1))
                            // Not to the button that shows the password. Shift and Tab goes there.
                            Keys.onTabPressed: event => {
                                const next = root.after(index);
                                event.accepted = next !== null;
                                if (next) {
                                    root.goTo(next);
                                }
                            }

                            QQC2.Menu {
                                id: names

                                Repeater {
                                    model: field.modelData.choices

                                    QQC2.MenuItem {
                                        required property var modelData

                                        text: modelData[0]
                                        onTriggered: {
                                            field.text = modelData[0]
                                            fields.itemAt(fields.count - 1).text = modelData[1]
                                        }
                                    }
                                }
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
            Component.onCompleted: {
                const [yes, no] = [QQC2.DialogButtonBox.Ok, QQC2.DialogButtonBox.Cancel].map(b => standardButton(b))
                yes.enabled = Qt.binding(() => root.fits)
                yes.text = root.ask.yes || yes.text
                no.text = root.ask.no || no.text
                if (root.ask.other) {
                    addItem(third.createObject(this))
                }
            }

            Component {
                id: third

                QQC2.Button {
                    text: root.ask.other
                    QQC2.DialogButtonBox.buttonRole: QQC2.DialogButtonBox.ActionRole
                    onClicked: Talk.other()
                    Keys.onReturnPressed: clicked()
                    Keys.onEnterPressed: clicked()
                }
            }

            onAccepted: root.accept()
            onRejected: Talk.cancel()
            Keys.onReturnPressed: standardButton(QQC2.DialogButtonBox.Cancel).activeFocus ? Talk.cancel() : root.accept()
            Keys.onEnterPressed: event => Keys.returnPressed(event)
        }
    }
}
