// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: page

    required property var what
    readonly property bool fits: true
    readonly property bool isEmpty: what.body.length === 0 && what.choices.length === 0
    // Without a change, it stays what the program has said.
    property var chosen: what.choices.map(c => c.chosen)

    function reply(): var { return {choices: chosen} }

    spacing: Kirigami.Units.largeSpacing

    QQC2.Label {
        Layout.fillWidth: true
        text: page.what.body
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        visible: text.length > 0
    }

    Repeater {
        model: page.what.choices

        ColumnLayout {
            id: choice

            required property var modelData
            required property int index

            spacing: Kirigami.Units.smallSpacing

            QQC2.CheckBox {
                Layout.fillWidth: true
                text: choice.modelData.label.replace(/&/g, "&&")
                checked: choice.modelData.chosen === "true"
                visible: choice.modelData.all.length === 0
                onToggled: page.chosen[choice.index] = checked ? "true" : "false"
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: choice.modelData.label
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                visible: choice.modelData.all.length > 0
            }

            QQC2.ComboBox {
                Layout.fillWidth: true
                model: choice.modelData.all.map(([id, name]) => name)
                currentIndex: choice.modelData.all.findIndex(([id, name]) => id === choice.modelData.chosen)
                Accessible.name: choice.modelData.label
                visible: choice.modelData.all.length > 0
                onActivated: index => page.chosen[choice.index] = choice.modelData.all[index][0]
            }
        }
    }
}
