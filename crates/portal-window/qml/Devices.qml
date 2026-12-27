// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: page

    required property var what
    property var kept: what.devices.map((d, i) => i)
    readonly property bool fits: kept.length > 0
    readonly property bool isEmpty: false

    function reply(): var { return {kept} }

    spacing: Kirigami.Units.smallSpacing

    Repeater {
        model: page.what.devices

        RowLayout {
            id: device

            required property var modelData
            required property int index

            visible: page.kept.includes(index)

            ColumnLayout {
                spacing: 0

                QQC2.Label {
                    Layout.fillWidth: true
                    text: device.modelData[0]
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    text: device.modelData[1]
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.disabledTextColor
                    visible: text.length > 0
                }
            }

            QQC2.Button {
                icon.name: "list-remove"
                Accessible.name: device.modelData[0]
                onClicked: page.kept = page.kept.filter(i => i !== device.index)
            }
        }
    }
}
